//! DanyWhere: the app's [`Surface`]: the recording overlay and the tray.
//!
//! Each method calls the overlay's or the tray's own function, exactly as
//! the core and the adapters called it before they went through the port
//! (step 1d2 of the backend rework), so the main thread, the order of what
//! the overlay shows and its timers stay where they were.

use crate::app_ports::AppSide;
use crate::overlay;
use crate::tray;
use danywhere_core::app_profiles::OverlayProfile;
use danywhere_core::notices::Notice;
use danywhere_core::settings::AppSettings;
use danywhere_core::surface::Surface;
use danywhere_core::transcription_coordinator::{
    DictationPhase, PhaseBoard, TranscriptionCoordinator,
};
use danywhere_core::tray_state::TrayIconState;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// The [`Surface`] on the `AppHandle` itself, for code that holds one
/// (decision N11; see [`AppSide`]): the port's methods that code holding a
/// handle calls, each calling the port on the handle's [`AppSide`].
pub trait SurfaceExt {
    fn dictation_in_progress(&self) -> bool;
    fn dictation_phase(&self) -> TrayIconState;
    fn refresh_tray(&self);
    fn hide_overlay(&self);
    fn show_clipboard_notice(&self, duration: Duration);
}

/// DanyWhere: the dictation's phase as the transcription coordinator
/// published it last: the one place that knows whether a dictation runs.
/// Idle before the coordinator exists.
pub(crate) fn phase_now(app: &AppHandle) -> DictationPhase {
    app.try_state::<TranscriptionCoordinator>()
        .map_or(DictationPhase::Idle, |coordinator| coordinator.phase())
}

/// The coordinator's board, where it publishes the phase; an empty one,
/// idle, before the coordinator is there.
pub(crate) fn phase_board<R: tauri::Runtime>(app: &AppHandle<R>) -> PhaseBoard {
    app.try_state::<TranscriptionCoordinator>()
        .map(|coordinator| coordinator.phase_board())
        .unwrap_or_default()
}

impl Surface for AppSide {
    fn dictation_in_progress(&self) -> bool {
        phase_now(&self.0).in_progress()
    }
    fn dictation_phase(&self) -> TrayIconState {
        phase_now(&self.0).tray()
    }
    fn refresh_tray(&self) {
        tray::refresh_tray_icon(&self.0);
    }
    fn rebuild_tray_menu(&self) {
        tray::rebuild_tray_menu(&self.0);
    }
    fn overlay_session_showing(&self) -> bool {
        overlay::session_owns_overlay(&self.0)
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
    fn hide_overlay_after(&self, linger: danywhere_core::live_text_end::Linger) {
        overlay::hide_recording_overlay_after(&self.0, linger);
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
    fn show_one_profile_notice(&self, duration: Duration) {
        overlay::show_one_profile_notice(&self.0, duration);
    }
    fn show_profile_notice(&self, profile: OverlayProfile, duration: Duration) {
        overlay::show_profile_notice(&self.0, profile, duration);
    }
    fn show_overlay_notice(&self, notice: &Notice) {
        overlay::show_overlay_notice(&self.0, notice);
    }
    fn owe_overlay_notice(&self, notice: &Notice) -> bool {
        crate::app_ports::dictation_state(&self.0)
            .sessions()
            .owe_while(notice.clone(), || overlay::session_owns_overlay(&self.0))
    }
    fn dismiss_overlay_notice(&self) {
        overlay::dismiss_overlay_notice(&self.0);
    }
    fn set_dictation_profile(
        &self,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: Option<danywhere_core::server_sign::SignRun<'_>>,
    ) {
        overlay::set_dictation_profile(&self.0, look, profile, run);
    }
    fn redo_at_end_sign(
        &self,
        session: u64,
        look: &AppSettings,
        profile: Option<OverlayProfile>,
        run: danywhere_core::server_sign::SignRun<'_>,
    ) -> Option<u64> {
        crate::app_ports::dictation_state(&self.0).redo_at_end(
            session,
            look,
            profile.as_ref(),
            run,
            &crate::dictation_place::sign_port(&self.0),
        )
    }
    fn redo_sign(
        &self,
        session: u64,
        outside: Option<&AppSettings>,
        profile: Option<OverlayProfile>,
        run: danywhere_core::server_sign::SignRun<'_>,
    ) -> Option<u64> {
        crate::app_ports::dictation_state(&self.0).redo_run(
            session,
            outside,
            profile.as_ref(),
            run,
            &crate::dictation_place::sign_port(&self.0),
        )
    }
    fn redo_sign_over(&self, run: u64) {
        crate::app_ports::dictation_state(&self.0)
            .redo_over(run, &crate::dictation_place::sign_port(&self.0));
    }
    fn set_dictation_context(&self, sends: bool) {
        overlay::set_dictation_context(&self.0, sends);
    }
    fn set_waiting_keys(&self, keys: u32) {
        overlay::set_waiting_keys(&self.0, keys);
    }
    fn set_dictation_pieces(
        &self,
        pieces: Option<danywhere_core::collected_pill::DictationPieces>,
    ) {
        overlay::set_dictation_pieces(&self.0, pieces);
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

    /// DanyWhere: "Forward typed keys" holds what was typed as long as the
    /// step may take (`typed_keys::Keeper::on_step`).
    fn work_step(&self, session: Option<u64>, limit: Duration) {
        if let Some(typed) = crate::shortcut::typed_keys::of(&self.0) {
            typed.on_step(session, limit);
        }
    }
}

impl SurfaceExt for AppHandle {
    fn dictation_in_progress(&self) -> bool {
        Surface::dictation_in_progress(&AppSide::of(self))
    }
    fn dictation_phase(&self) -> TrayIconState {
        Surface::dictation_phase(&AppSide::of(self))
    }
    fn refresh_tray(&self) {
        Surface::refresh_tray(&AppSide::of(self))
    }
    fn hide_overlay(&self) {
        Surface::hide_overlay(&AppSide::of(self))
    }
    fn show_clipboard_notice(&self, duration: Duration) {
        Surface::show_clipboard_notice(&AppSide::of(self), duration)
    }
}
