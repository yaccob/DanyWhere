//! DanyWhere: the app's [`Surface`]: the recording overlay and the tray.
//!
//! Each method calls the overlay's or the tray's own function, exactly as
//! the core and the adapters called it before they went through the port
//! (step 1d2 of the backend rework), so the main thread, the order of what
//! the overlay shows and its timers stay where they were.

use crate::app_ports::AppSide;
use crate::app_profiles::OverlayProfile;
use crate::notices::Notice;
use crate::overlay;
use crate::overlay_look::DictationSelection;
use crate::settings::AppSettings;
use crate::surface::Surface;
use crate::tray;
use crate::tray_state::TrayIconState;
use std::time::Duration;
use tauri::AppHandle;

/// The [`Surface`] on the `AppHandle` itself, for code that holds one
/// (decision N11; see [`AppSide`]): the port's methods that code holding a
/// handle calls, each calling the port on the handle's [`AppSide`].
pub trait SurfaceExt {
    fn dictation_in_progress(&self) -> bool;
    fn dictation_phase(&self) -> TrayIconState;
    fn set_tray_state(&self, state: TrayIconState);
    fn refresh_tray(&self);
    fn show_transcribing_overlay(&self);
    fn show_processing_overlay(&self);
    fn hide_overlay(&self);
    fn show_clipboard_notice(&self, duration: Duration);
    fn set_dictation_profile(&self, settings: &AppSettings, profile: Option<OverlayProfile>);
}

impl Surface for AppSide {
    fn dictation_in_progress(&self) -> bool {
        tray::dictation_in_progress(&self.0)
    }
    fn dictation_phase(&self) -> TrayIconState {
        tray::dictation_phase(&self.0)
    }
    fn set_tray_state(&self, state: TrayIconState) {
        tray::set_tray_state(&self.0, state);
    }
    fn refresh_tray(&self) {
        tray::refresh_tray_icon(&self.0);
    }
    fn rebuild_tray_menu(&self) {
        tray::rebuild_tray_menu(&self.0);
    }
    fn overlay_session_showing(&self) -> bool {
        overlay::is_session_showing()
    }
    fn show_transcribing_overlay(&self) {
        overlay::show_transcribing_overlay(&self.0);
    }
    fn show_processing_overlay(&self) {
        overlay::show_processing_overlay(&self.0);
    }
    fn hide_overlay(&self) {
        overlay::hide_recording_overlay(&self.0);
    }
    fn show_clipboard_notice(&self, duration: Duration) {
        overlay::show_clipboard_notice(&self.0, duration);
    }
    fn show_ready_notice(&self, keys: Option<String>, duration: Duration) {
        overlay::show_ready_notice(&self.0, keys, duration);
    }
    fn hide_ready_notice(&self) {
        overlay::hide_ready_notice(&self.0);
    }
    fn show_not_ready_notice(&self, duration: Duration) {
        overlay::show_not_ready_notice(&self.0, duration);
    }
    fn show_word_list_notice(&self, name: Option<String>, duration: Duration) {
        overlay::show_word_list_notice(&self.0, name, duration);
    }
    fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration) {
        overlay::show_profile_notice(&self.0, profile, duration);
    }
    fn show_overlay_notice(&self, notice: &Notice) {
        overlay::show_overlay_notice(&self.0, notice);
    }
    fn dismiss_overlay_notice(&self) {
        overlay::dismiss_overlay_notice(&self.0);
    }
    fn set_dictation_profile(&self, settings: &AppSettings, profile: Option<OverlayProfile>) {
        overlay::set_dictation_profile(&self.0, settings, profile);
    }
    fn set_dictation_context(&self, sends: bool) {
        overlay::set_dictation_context(&self.0, sends);
    }
    fn set_dictation_selection(&self, selection: Option<DictationSelection>) {
        overlay::set_dictation_selection(&self.0, selection);
    }
    fn update_overlay_position(&self) {
        overlay::update_overlay_position(&self.0);
    }
    fn set_overlay_enabled(&self, enabled: bool) {
        overlay::update_overlay_enabled_cache(enabled);
    }
    fn show_levels(&self, levels: &[f32]) {
        overlay::emit_levels(&self.0, levels);
    }
}

impl SurfaceExt for AppHandle {
    fn dictation_in_progress(&self) -> bool {
        Surface::dictation_in_progress(&AppSide::of(self))
    }
    fn dictation_phase(&self) -> TrayIconState {
        Surface::dictation_phase(&AppSide::of(self))
    }
    fn set_tray_state(&self, state: TrayIconState) {
        Surface::set_tray_state(&AppSide::of(self), state)
    }
    fn refresh_tray(&self) {
        Surface::refresh_tray(&AppSide::of(self))
    }
    fn show_transcribing_overlay(&self) {
        Surface::show_transcribing_overlay(&AppSide::of(self))
    }
    fn show_processing_overlay(&self) {
        Surface::show_processing_overlay(&AppSide::of(self))
    }
    fn hide_overlay(&self) {
        Surface::hide_overlay(&AppSide::of(self))
    }
    fn show_clipboard_notice(&self, duration: Duration) {
        Surface::show_clipboard_notice(&AppSide::of(self), duration)
    }
    fn set_dictation_profile(&self, settings: &AppSettings, profile: Option<OverlayProfile>) {
        Surface::set_dictation_profile(&AppSide::of(self), settings, profile)
    }
}
