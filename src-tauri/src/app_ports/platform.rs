//! DanyWhere: the app's side of the platform adapters' port
//! ([`danywhere_platform::platform_host::PlatformHost`], strand A4 of the backend
//! rework): the main thread, the shared Enigo and the clipboard plugin of
//! Tauri, the app's identifier, and what only the app does with a read
//! selection or a service call.

use std::sync::Arc;

use tauri::image::Image;
use tauri::Manager;
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::AppSide;
use danywhere_platform::input::EnigoState;
#[cfg(target_os = "macos")]
use danywhere_platform::insert_service::ServiceKind;
use danywhere_platform::pasteboard_turn::in_turn;
use danywhere_platform::platform_host::{ClipboardImage, Host, PendingRestore, PlatformHost};

/// The app as the platform adapters' [`Host`].
pub fn host(app: &tauri::AppHandle) -> Host {
    Arc::new(AppSide::of(app))
}

impl PlatformHost for AppSide {
    fn run_on_main_thread(&self, task: Box<dyn FnOnce() + Send + 'static>) -> Result<(), String> {
        self.0.run_on_main_thread(task).map_err(|e| e.to_string())
    }

    fn enigo(&self) -> Option<&EnigoState> {
        self.0.try_state::<EnigoState>().map(|state| state.inner())
    }

    // The clipboard plugin's calls take the turn every access to a pasteboard
    // takes on macOS (`pasteboard_turn`); elsewhere they run as they are.
    fn clipboard_read_text(&self) -> Result<String, String> {
        in_turn("Reading text from the clipboard", || {
            self.0.clipboard().read_text().map_err(|e| e.to_string())
        })?
    }

    fn clipboard_write_text(&self, text: &str) -> Result<(), String> {
        in_turn("Writing text to the clipboard", || {
            self.0
                .clipboard()
                .write_text(text)
                .map_err(|e| e.to_string())
        })?
    }

    fn clipboard_read_image(&self) -> Result<ClipboardImage, String> {
        let image = in_turn("Reading an image from the clipboard", || {
            self.0.clipboard().read_image().map_err(|e| e.to_string())
        })??;
        Ok(ClipboardImage {
            rgba: image.rgba().to_vec(),
            width: image.width(),
            height: image.height(),
        })
    }

    fn clipboard_write_image(&self, image: &ClipboardImage) -> Result<(), String> {
        let image = Image::new_owned(image.rgba.clone(), image.width, image.height);
        in_turn("Writing an image to the clipboard", || {
            self.0
                .clipboard()
                .write_image(&image)
                .map_err(|e| e.to_string())
        })?
    }

    fn clipboard_clear(&self) -> Result<(), String> {
        // Where DanyWhere saves and puts back the whole clipboard itself,
        // it empties it the same way as it puts it back.
        if danywhere_platform::clipboard_snapshot::whole_clipboard() {
            return danywhere_platform::clipboard_snapshot::write_back_general(&Default::default());
        }
        in_turn("Emptying the clipboard", || {
            self.0.clipboard().clear().map_err(|e| e.to_string())
        })?
    }

    fn clipboard_is_empty(&self) -> Result<bool, String> {
        danywhere_platform::clipboard_probe::is_empty()
    }

    fn clipboard_marks(&self) -> Option<Vec<String>> {
        danywhere_platform::clipboard_probe::marks_readable()
    }

    #[cfg(windows)]
    fn clipboard_owner(&self) -> danywhere_core::selection_request::automation::ClipboardOwner {
        danywhere_platform::selected_text::clipboard_owner()
    }

    fn clipboard_write_marked_text(&self, text: &str, marks: &[String]) -> Result<(), String> {
        if marks.is_empty() {
            return self.clipboard_write_text(text);
        }
        danywhere_platform::clipboard_probe::write_marked_text(text, marks)
    }

    fn clipboard_snapshot(
        &self,
    ) -> Option<danywhere_platform::clipboard_snapshot::ClipboardSnapshot> {
        danywhere_platform::clipboard_snapshot::capture_general()
    }

    fn clipboard_restore_snapshot(
        &self,
        snapshot: &danywhere_platform::clipboard_snapshot::ClipboardSnapshot,
    ) -> Result<(), String> {
        danywhere_platform::clipboard_snapshot::write_back_general(snapshot)
    }

    fn clipboard_write_transient_text(&self, text: &str) -> Result<(), String> {
        if !danywhere_platform::clipboard_snapshot::whole_clipboard() {
            return self.clipboard_write_text(text);
        }
        danywhere_platform::clipboard_snapshot::write_dictation_general(text, true)
    }

    fn clipboard_change_count(&self) -> Option<i64> {
        danywhere_platform::clipboard_probe::change_count()
    }

    fn pending_restore(&self) -> Option<&PendingRestore> {
        self.0
            .try_state::<PendingRestore>()
            .map(|state| state.inner())
    }

    #[cfg(target_os = "linux")]
    fn primary_selection(
        &self,
    ) -> Option<Arc<danywhere_platform::primary_selection::PrimarySelection>> {
        self.0
            .try_state::<Arc<danywhere_platform::primary_selection::PrimarySelection>>()
            .map(|state| state.inner().clone())
    }

    fn app_identifier(&self) -> String {
        self.0.config().identifier.clone()
    }

    fn own_keys(&self) -> Option<danywhere_core::own_keys::OwnKeys> {
        self.0
            .try_state::<danywhere_core::dictation_state::DictationState>()
            .map(|state| state.own_keys().clone())
    }

    fn own_key_reach(
        &self,
        ways: &[danywhere_core::own_keys::KeyWay],
    ) -> danywhere_core::own_keys::Reach {
        super::own_keys::reach(&self.0, ways)
    }

    fn keys_here(&self) -> danywhere_core::key_combo::keys_here::KeysHere {
        super::key_labels::keys_here(&self.0)
    }

    fn step_aside(&self) -> Box<dyn danywhere_core::own_keys::StepAside + '_> {
        Box::new(super::own_keys::ShortcutsAside::new(&self.0))
    }

    fn while_a_key_is_held(&self, wait: &mut dyn FnMut()) {
        match self
            .0
            .try_state::<danywhere_core::dictation_state::DictationState>()
        {
            Some(state) => state.delivery_turn().while_a_key_is_held(wait),
            None => wait(),
        }
    }

    fn shortcuts_on_key(&self, key: danywhere_core::append_text::AppendKey) -> Option<bool> {
        super::own_keys::shortcuts_on_key(&self.0, key)
    }

    fn own_keys_sent(&self, sent: &Result<(), danywhere_core::own_keys::Unsent>) {
        super::own_keys::sent(&self.0, sent);
    }

    #[cfg(target_os = "macos")]
    fn answer_service(&self, kind: ServiceKind, pump: &mut dyn FnMut()) -> Option<String> {
        super::insert_service::answer_service(&self.0, kind, pump)
    }
}
